//! The combine alone: every input counts, and every field goes in with its length.

use super::{Bound, COMBINE_STACK_WIPE, Transcript, run_inner};
use crate::catalogue::{AlgorithmFacts, AlgorithmId, CombinerKey, facts_of};
use crate::envelope::{CapsuleClass, Purpose};
use crate::error::Error;
use zeroize::Zeroizing;

#[derive(Clone)]
struct Part {
    facts: AlgorithmFacts,
    secret: Vec<u8>,
    encapsulation: Vec<u8>,
    key: Vec<u8>,
}

/// A part of the row's sizes with bytes the test knows: the combine reads bytes and
/// lengths, never an algorithm.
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

/// The promise: the loop and the combine copy no part's secret and no wrap secret
/// to the stack, in the build this test is compiled in, whatever its optimization.
/// After a run, stack painting finds below the caller none of the parts' secrets
/// and no copy of the wrap secret: the hash state is on the heap, and the wrap
/// secret is written by reference into the caller's wiped heap storage, never
/// returned by value. The loop is probed here bare, without the stack wipe that
/// follows it on every path, and reaches less deep than that wipe
/// (`COMBINE_STACK_WIPE`). The steps here only hand a secret to the transcript: a
/// row's own step wipes its own reach (`catalogue::tests`). The test asserts no
/// depth that a build's frame layout decides, so it holds or fails for the build it
/// runs in: run it with the crate at each `opt-level` to show each.
#[cfg(all(
    any(target_arch = "x86_64", target_arch = "aarch64"),
    any(target_os = "linux", target_os = "macos")
))]
#[test]
fn the_loop_and_the_combine_copy_no_parts_secret_to_the_stack() {
    use crate::stack_probe;
    let inputs = Inputs {
        parts: [
            AlgorithmId::X25519,
            AlgorithmId::ML_KEM_1024,
            AlgorithmId::HQC_5,
        ]
        .iter()
        .enumerate()
        .map(|(i, id)| part(*id, 40 * i + 3))
        .collect(),
        class: CapsuleClass::KeptForYears,
        purpose: Purpose::EscrowRecipient,
        vault_id: b"vault-1".to_vec(),
        recipient: b"escrow-e".to_vec(),
        epoch: 5,
    };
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
    eprintln!(
        "parts: the loop and the combine reached {} bytes below their caller; the wrap secret is at {:?}",
        after.depth(),
        after.depth_of(&wrap_secret)
    );
    assert!(
        after.depth() < COMBINE_STACK_WIPE,
        "deeper than the combine's own wipe"
    );
    for (i, part) in inputs.parts.iter().enumerate() {
        assert_eq!(
            after.depth_of(&part.secret),
            None,
            "the secret of part {i} is on the stack"
        );
    }
    assert_eq!(
        after.depth_of(&wrap_secret),
        None,
        "the wrap secret is on the stack"
    );
}

/// The promise, per list the drill uses (the pair in the list form, with FrodoKEM,
/// with HQC, with both): each input of the combine, changed alone, changes the wrap
/// secret, and no two of the changes give the same one. The inputs are every part's
/// algorithm id, secret, encapsulation and key (first and last byte of each), what
/// the combine takes of the key, the parts present and their order, where one field
/// ends and the next begins, and the class, the purpose, the vault, the recipient
/// and the object epoch.
#[test]
fn every_input_of_the_combine_changes_the_wrap_secret() {
    use AlgorithmId as Id;
    let lists: [&[Id]; 4] = [
        &[Id::X25519, Id::ML_KEM_1024],
        &[Id::X25519, Id::ML_KEM_1024, Id::FRODO_KEM_1344_AES],
        &[Id::X25519, Id::ML_KEM_1024, Id::HQC_5],
        &[
            Id::X25519,
            Id::ML_KEM_1024,
            Id::FRODO_KEM_1344_AES,
            Id::HQC_5,
        ],
    ];
    for ids in lists {
        let base = Inputs {
            parts: ids
                .iter()
                .enumerate()
                .map(|(i, id)| part(*id, 16 * i))
                .collect(),
            class: CapsuleClass::KeptForYears,
            purpose: Purpose::EscrowRecipient,
            vault_id: b"vault-1".to_vec(),
            recipient: b"escrow-e".to_vec(),
            epoch: 5,
        };
        let mut changed: Vec<(String, Inputs)> = Vec::new();
        let mut change = |what: String, edit: &dyn Fn(&mut Inputs)| {
            let mut inputs = base.clone();
            edit(&mut inputs);
            changed.push((what, inputs));
        };
        for i in 0..ids.len() {
            change(format!("part {i}: id"), &|x| {
                x.parts[i].facts.id.0 ^= 0x0400
            });
            change(
                format!("part {i}: what the combine takes of the key"),
                &|x| {
                    x.parts[i].facts.combiner_key = CombinerKey::Digest;
                },
            );
            for last in [false, true] {
                let at = |bytes: &[u8]| if last { bytes.len() - 1 } else { 0 };
                change(format!("part {i}: secret, last byte {last}"), &|x| {
                    let at = at(&x.parts[i].secret);
                    x.parts[i].secret[at] ^= 0x01;
                });
                change(format!("part {i}: encapsulation, last byte {last}"), &|x| {
                    let at = at(&x.parts[i].encapsulation);
                    x.parts[i].encapsulation[at] ^= 0x80;
                });
                change(format!("part {i}: key, last byte {last}"), &|x| {
                    let at = at(&x.parts[i].key);
                    x.parts[i].key[at] ^= 0x01;
                });
            }
            // The same bytes with one boundary moved: the secret's last byte stands
            // first in the encapsulation, and the encapsulation's last in the key.
            change(format!("part {i}: secret one byte shorter"), &|x| {
                let byte = x.parts[i].secret.pop().expect("byte");
                x.parts[i].encapsulation.insert(0, byte);
            });
            change(format!("part {i}: encapsulation one byte shorter"), &|x| {
                let byte = x.parts[i].encapsulation.pop().expect("byte");
                x.parts[i].key.insert(0, byte);
            });
            change(format!("without part {i}"), &|x| drop(x.parts.remove(i)));
        }
        change("the first two parts in the other order".into(), &|x| {
            x.parts.swap(0, 1)
        });
        change("the last part twice".into(), &|x| {
            x.parts.push(x.parts.last().expect("part").clone());
        });
        for class in [
            CapsuleClass::BetweenYourMachines,
            CapsuleClass::ToSomeoneElse,
        ] {
            change(format!("class {class:?}"), &|x| x.class = class);
        }
        change("purpose".into(), &|x| x.purpose = Purpose::WorldDek);
        change("vault".into(), &|x| x.vault_id[0] ^= 0x01);
        change("recipient".into(), &|x| x.recipient[7] ^= 0x01);
        change("the vault's last byte to the recipient".into(), &|x| {
            let byte = x.vault_id.pop().expect("byte");
            x.recipient.insert(0, byte);
        });
        change("epoch, low byte".into(), &|x| x.epoch ^= 1);
        change("epoch, high byte".into(), &|x| x.epoch ^= 1 << 56);

        let mut seen = vec![("nothing".to_string(), combine(&base))];
        assert_eq!(
            combine(&base),
            combine(&base.clone()),
            "the combine is a function"
        );
        for (what, inputs) in &changed {
            let secret = combine(inputs);
            if let Some((other, _)) = seen.iter().find(|(_, seen)| *seen == secret) {
                panic!(
                    "{} parts: changing {what} gives the secret of changing {other}",
                    ids.len()
                );
            }
            seen.push((what.clone(), secret));
        }
        assert!(seen.len() > 12 * ids.len(), "{}", seen.len());
    }
}

/// F4 of the combiner's review: an explicit failure of a part's step after the
/// preflight runs the same transcript, key schedule and payload cipher as an open that
/// holds, and the reject flag refuses and wipes whatever plaintext the cipher gave.
mod rejection {
    use crate::catalogue::{
        Algorithm, AlgorithmFacts, AlgorithmId, CombinerKey, Draw, Family, PartEncapsulation,
        PartKeyPair, PartKind, PartProvider, PartSizes,
    };
    use crate::envelope::CapsuleList;
    use crate::envelope::parts::{Bound, open, rejection_value};
    use crate::envelope::{
        CapsuleClass, OpenKey, OpenPolicy, PartKey, PartRecipient, Purpose, SealKey, SealParams,
        WrapParams, WrapType, seal,
    };
    use crate::error::{Error, Result};
    use crate::keys::{Argon2Cost, PartSecret};
    use crate::suite::SuiteId;

    const SIZES: PartSizes = PartSizes {
        public_key: 32,
        secret_key: 32,
        encapsulation: 32,
        shared_secret: 32,
    };
    const ENCAPSULATION: [u8; 32] = [0x45; 32];

    /// The value R a capsule of this part was sealed with: the part's own rejection value
    /// for the key, so the one part that FAILS at the open still meets the seal's secret.
    fn sealed_value(key: &[u8]) -> [u8; 32] {
        let mut value = [0u8; 32];
        rejection_value(key, &ENCAPSULATION, &mut value);
        value
    }

    /// A stand-in part: its seal yields R; its open yields R (`fails: false`) or fails
    /// explicitly (`fails: true`). Both opens absorb the same bytes into the transcript.
    struct Gives {
        fails: bool,
    }

    impl PartProvider for Gives {
        fn sizes(&self) -> PartSizes {
            SIZES
        }
        fn generate_key(&self, _: &mut Draw<'_>) -> Result<PartKeyPair> {
            Err(Error::Rng)
        }
        fn encapsulate(&self, public_key: &[u8], _: &mut Draw<'_>) -> Result<PartEncapsulation> {
            Ok(PartEncapsulation {
                encapsulation: ENCAPSULATION.to_vec(),
                shared_secret: PartSecret::from_slice(&sealed_value(public_key)),
            })
        }
        fn decapsulate(&self, secret_key: &[u8], _: &[u8]) -> Result<PartSecret> {
            if self.fails {
                Err(Error::OpenFailed)
            } else {
                Ok(PartSecret::from_slice(&sealed_value(secret_key)))
            }
        }
        fn self_test(&self) -> Result<()> {
            Ok(())
        }
    }

    struct Zeros;

    impl rand_core::TryRng for Zeros {
        type Error = core::convert::Infallible;
        fn try_next_u32(&mut self) -> core::result::Result<u32, Self::Error> {
            Ok(0)
        }
        fn try_next_u64(&mut self) -> core::result::Result<u64, Self::Error> {
            Ok(0)
        }
        fn try_fill_bytes(&mut self, dst: &mut [u8]) -> core::result::Result<(), Self::Error> {
            dst.fill(0);
            Ok(())
        }
    }

    impl rand_core::TryCryptoRng for Zeros {}

    fn part(provider: &Gives) -> Algorithm<'_> {
        let facts = AlgorithmFacts {
            id: AlgorithmId(0x7f01),
            name: "test-gives-its-rejection-value",
            kind: PartKind::SharedSecret,
            family: Family::SharedSecret,
            sizes: SIZES,
            combiner_key: CombinerKey::Whole,
        };
        Algorithm::stand_in(facts, provider)
    }

    /// The promise: a failing open and a passing open of one capsule write the SAME wrap
    /// secret (the transcript ran whole, the failing part's rejection value in its
    /// secret's place) and derive the same payload key, which opens the payload; only
    /// the reject flag tells them apart, and it refuses with the word of a wrong key and
    /// leaves the caller's plaintext buffer wiped.
    ///
    /// The ONLY test that goes red when an open drops the reject flag of a failed part.
    #[test]
    fn a_failing_and_a_passing_open_take_the_same_steps() {
        let (holds, fails) = (Gives { fails: false }, Gives { fails: true });
        let (holding, failing) = (part(&holds), part(&fails));
        let key: [u8; 32] = core::array::from_fn(|i| (i * 29 + 3) as u8);
        let private = PartSecret::from_slice(&key);
        let class = CapsuleClass::BetweenYourMachines;
        let suite = SuiteId::XCHACHA20POLY1305_V1;
        let params = SealParams {
            suite,
            purpose: Purpose::EscrowRecipient,
            epoch: 2,
            key_id: b"key-1",
            recipient: b"escrow-e",
            vault_id: b"vault-1",
        };
        let policy = OpenPolicy {
            purpose: params.purpose,
            vault_id: params.vault_id,
            recipient: params.recipient,
            key_id: params.key_id,
            wraps: &[WrapType::HybridCapsule],
            aead_suites: &[suite],
            kem_suites: &[CapsuleList::EXCHANGE],
            min_epoch: 1,
            argon2_max: Argon2Cost::RFC9106_SECOND,
        };
        let to = [PartRecipient {
            part: &holding,
            public_key: &key,
            key_record: [9; 16],
        }];
        let sealed = seal(
            &params,
            SealKey::Parts {
                class,
                recipients: &to,
            },
            b"payload",
            &mut Zeros,
        )
        .expect("seal");
        let with = |part| {
            [PartKey {
                part,
                secret_key: &private,
                public_key: &key,
            }]
        };
        let (with_holding, with_failing) = (with(&holding), with(&failing));

        let WrapParams::Parts(list) = &sealed.header().wrap_params else {
            panic!("a list")
        };
        let bound = Bound {
            class,
            purpose: params.purpose,
            vault_id: params.vault_id,
            recipient: params.recipient,
            epoch: params.epoch,
        };
        let (mut passed, mut failed) = ([0u8; 32], [0u8; 32]);
        assert_eq!(open(list, &with_holding, &bound, &mut passed), Ok(false));
        assert_eq!(
            open(list, &with_failing, &bound, &mut failed),
            Ok(true),
            "the reject flag"
        );
        assert!(
            failed == passed && failed != [0; 32],
            "the failing open finished the same transcript"
        );

        assert_eq!(
            &sealed
                .open(
                    OpenKey::Parts {
                        class,
                        keys: &with_holding
                    },
                    &policy
                )
                .expect("open")[..],
            b"payload"
        );
        assert_eq!(
            sealed
                .open(
                    OpenKey::Parts {
                        class,
                        keys: &with_failing
                    },
                    &policy
                )
                .err(),
            Some(Error::OpenFailed),
            "the cipher opened it; the flag refused"
        );
        let mut buffer = [0xaa; 7];
        let into = sealed.open_with_aad_into(
            OpenKey::Parts {
                class,
                keys: &with_failing,
            },
            &policy,
            &[],
            &mut buffer,
        );
        assert_eq!(
            (into, buffer),
            (Err(Error::OpenFailed), [0; 7]),
            "and the plaintext it wrote is wiped"
        );
    }
}

/// What a refused seal and a refused open leave on the stack, probed through the
/// crate's own `seal` and `Envelope::open`.
#[cfg(all(
    any(target_arch = "x86_64", target_arch = "aarch64"),
    any(target_os = "linux", target_os = "macos")
))]
mod refusal {
    use crate::catalogue::{
        Algorithm, AlgorithmFacts, AlgorithmId, CombinerKey, Draw, Family, PartEncapsulation,
        PartKeyPair, PartKind, PartProvider, PartSizes,
    };
    use crate::envelope::parts::{Bound, open};
    use crate::envelope::{
        CapsuleClass, CapsuleList, OpenKey, OpenPolicy, PartKey, PartRecipient, Purpose, SealKey,
        SealParams, WrapParams, WrapType, seal,
    };
    use crate::error::{Error, Result};
    use crate::keys::{Argon2Cost, PartSecret};
    use crate::stack_probe;
    use crate::suite::SuiteId;

    const SIZES: PartSizes = PartSizes {
        public_key: 32,
        secret_key: 32,
        encapsulation: 32,
        shared_secret: 32,
    };

    /// The secret a step of [`LeavesItsSecret`] makes of a key.
    fn secret_of(key: &[u8]) -> [u8; 32] {
        core::array::from_fn(|i| key[i] ^ (i as u8).wrapping_mul(11).wrapping_add(0x5a))
    }

    /// A part that is no row of the catalogue and wipes nothing: its step works its
    /// secret out in 4 KB of its own frame and leaves it there, below the combine.
    struct LeavesItsSecret {
        fails: bool,
    }

    impl LeavesItsSecret {
        #[inline(never)]
        fn step(&self, key: &[u8], refusal: Error) -> Result<PartSecret> {
            if self.fails {
                return Err(refusal);
            }
            let mut work = [0u8; 4096];
            for chunk in work.chunks_exact_mut(32) {
                chunk.copy_from_slice(&secret_of(key));
            }
            Ok(PartSecret::from_slice(&std::hint::black_box(&work)[..32]))
        }
    }

    impl PartProvider for LeavesItsSecret {
        fn sizes(&self) -> PartSizes {
            SIZES
        }
        fn generate_key(&self, _: &mut Draw<'_>) -> Result<PartKeyPair> {
            Err(Error::Rng)
        }
        fn encapsulate(&self, public_key: &[u8], _: &mut Draw<'_>) -> Result<PartEncapsulation> {
            let shared_secret = self.step(public_key, Error::KemKeyRejected)?;
            Ok(PartEncapsulation {
                encapsulation: vec![0x45; 32],
                shared_secret,
            })
        }
        fn decapsulate(&self, secret_key: &[u8], _: &[u8]) -> Result<PartSecret> {
            self.step(secret_key, Error::OpenFailed)
        }
        fn self_test(&self) -> Result<()> {
            Ok(())
        }
    }

    struct Zeros;

    impl rand_core::TryRng for Zeros {
        type Error = core::convert::Infallible;
        fn try_next_u32(&mut self) -> core::result::Result<u32, Self::Error> {
            Ok(0)
        }
        fn try_next_u64(&mut self) -> core::result::Result<u64, Self::Error> {
            Ok(0)
        }
        fn try_fill_bytes(&mut self, dst: &mut [u8]) -> core::result::Result<(), Self::Error> {
            dst.fill(0);
            Ok(())
        }
    }

    impl rand_core::TryCryptoRng for Zeros {}

    fn part<'a>(id: u16, provider: &'a LeavesItsSecret) -> Algorithm<'a> {
        let facts = AlgorithmFacts {
            id: AlgorithmId(id),
            name: "test-leaves-its-secret",
            kind: PartKind::SharedSecret,
            family: Family::SharedSecret,
            sizes: SIZES,
            combiner_key: CombinerKey::Whole,
        };
        Algorithm::stand_in(facts, provider)
    }

    /// The promise: when one part's step succeeds and a later one fails, the seal
    /// and the open return before the key schedule and its stack wipe, and still
    /// leave no part's secret below their caller: the combine wipes the stack it
    /// and its steps ran on, on every path. The same holds when every step
    /// succeeds, and then no copy of the list's wrap secret is below the caller
    /// either: it went from the combine to the key schedule in wiped heap storage.
    /// Shown for the build this test is compiled in, as the test above.
    #[test]
    fn a_refused_seal_and_a_refused_open_leave_no_parts_secret_on_the_stack() {
        let (good, bad) = (
            LeavesItsSecret { fails: false },
            LeavesItsSecret { fails: true },
        );
        let (first, second, failing) =
            (part(0x7f01, &good), part(0x7f02, &good), part(0x7f02, &bad));
        let key: [u8; 32] = core::array::from_fn(|i| (i * 37 + 5) as u8);
        let (secret, private) = (secret_of(&key), PartSecret::from_slice(&key));
        let to = |part| PartRecipient {
            part,
            public_key: &key,
            key_record: [9; 16],
        };
        let with = |part| PartKey {
            part,
            secret_key: &private,
            public_key: &key,
        };
        let (to_good, to_bad) = ([to(&first), to(&second)], [to(&first), to(&failing)]);
        let (with_good, with_bad) = (
            [with(&first), with(&second)],
            [with(&first), with(&failing)],
        );
        let class = CapsuleClass::BetweenYourMachines;
        let suite = SuiteId::XCHACHA20POLY1305_V1;
        let params = SealParams {
            suite,
            purpose: Purpose::EscrowRecipient,
            epoch: 2,
            key_id: b"key-1",
            recipient: b"escrow-e",
            vault_id: b"vault-1",
        };
        let policy = OpenPolicy {
            purpose: params.purpose,
            vault_id: params.vault_id,
            recipient: params.recipient,
            key_id: params.key_id,
            wraps: &[WrapType::HybridCapsule],
            aead_suites: &[suite],
            kem_suites: &[CapsuleList::EXCHANGE],
            min_epoch: 1,
            argon2_max: Argon2Cost::RFC9106_SECOND,
        };
        let seal_to = |recipients| {
            let key = SealKey::Parts { class, recipients };
            seal(&params, key, b"payload", &mut Zeros)
        };
        let sealed = seal_to(&to_good).expect("seal");
        let open_with = |keys| sealed.open(OpenKey::Parts { class, keys }, &policy);
        assert_eq!(&open_with(&with_good).expect("open")[..], b"payload");
        // The wrap secret of that capsule, from the combine itself.
        let WrapParams::Parts(list) = &sealed.header().wrap_params else {
            panic!("a list");
        };
        let bound = Bound {
            class,
            purpose: params.purpose,
            vault_id: params.vault_id,
            recipient: params.recipient,
            epoch: params.epoch,
        };
        let mut wrap_secret = [0u8; 32];
        open(list, &with_good, &bound, &mut wrap_secret).expect("combine");
        assert_ne!(wrap_secret, [0u8; 32]);

        let span = 64 * 1024;
        let paths: [(&str, &mut dyn FnMut()); 4] = [
            ("a seal", &mut || drop(seal_to(&to_good).expect("seal"))),
            ("an open", &mut || {
                drop(open_with(&with_good).expect("open"))
            }),
            ("a refused seal", &mut || {
                assert_eq!(seal_to(&to_bad).err(), Some(Error::KemKeyRejected));
            }),
            ("a refused open", &mut || {
                assert_eq!(open_with(&with_bad).err(), Some(Error::OpenFailed));
            }),
        ];
        for (what, path) in paths {
            let below = stack_probe::run(span, path);
            assert_eq!(
                below.depth_of(&secret),
                None,
                "{what} left a part's secret on the stack"
            );
            assert_eq!(
                below.depth_of(&wrap_secret),
                None,
                "{what} left the wrap secret on the stack"
            );
        }
    }
}

/// The door: a step that unwinds does not skip the combine's stack wipe. A step
/// that left a copy of its part's secret in its own frame and then panicked leaves
/// none below the caller of the loop: the wipe is on a guard that the unwind runs.
#[cfg(all(
    any(target_arch = "x86_64", target_arch = "aarch64"),
    any(target_os = "linux", target_os = "macos")
))]
#[test]
fn a_step_that_unwinds_leaves_no_parts_secret_on_the_stack() {
    use super::run;
    use crate::stack_probe;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    let inputs = Inputs {
        parts: vec![part(AlgorithmId::X25519, 3)],
        class: CapsuleClass::KeptForYears,
        purpose: Purpose::EscrowRecipient,
        vault_id: b"vault-1".to_vec(),
        recipient: b"escrow-e".to_vec(),
        epoch: 5,
    };
    let (bound, secret) = (bound_of(&inputs), &inputs.parts[0].secret);
    // The copy is left 10 KB down, deeper than the panic's own frames write and
    // inside the wipe: seen there with the guard taken out.
    #[inline(never)]
    fn leave_a_copy_deep(secret: &[u8]) {
        let mut above = [0u8; 10 * 1024];
        std::hint::black_box(&mut above);
        leave_a_copy(secret);
    }
    #[inline(never)]
    fn leave_a_copy(secret: &[u8]) {
        let mut scratch = [0u8; 32];
        scratch.copy_from_slice(secret);
        std::hint::black_box(&scratch);
    }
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
