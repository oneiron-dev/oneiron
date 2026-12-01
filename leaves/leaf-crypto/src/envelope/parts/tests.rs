//! The combine alone: every input counts, and every field goes in with its length.

use super::{Bound, Transcript, run};
use crate::catalogue::{AlgorithmFacts, AlgorithmId, CombinerKey, facts_of};
use crate::envelope::{CapsuleClass, Purpose};
use crate::error::Error;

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
    *transcript.finish(&bound_of(inputs))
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

/// The promise: the loop and the combine copy no part's secret to the stack. After
/// a run, stack painting finds none of the parts' secrets below the caller, and the
/// wrap secret only in the frames that hold the result; the loop reaches less deep
/// than the stack wipe of the key schedule that always runs next (16 KB). The steps
/// here only hand a secret to the transcript: a row's own step wipes its own reach
/// (`catalogue::tests`). Measured on x86_64 Linux, rustc 1.96, 2026-12-01: the loop
/// reached 1,320 bytes below its caller in a release build and 3,408 in a dev build.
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
    let after = stack_probe::run(64 * 1024, &mut || {
        let secret = run(3, &bound, Error::OpenFailed, &mut step).expect("combine");
        assert_eq!(*secret, wrap_secret);
    });
    eprintln!(
        "parts: the loop and the combine reached {} bytes below their caller; the wrap secret is at {:?}",
        after.depth(),
        after.depth_of(&wrap_secret)
    );
    assert!(
        after.depth() < 16 * 1024,
        "deeper than the key schedule's wipe"
    );
    for (i, part) in inputs.parts.iter().enumerate() {
        assert!(
            after.depth_of(&part.secret).is_none(),
            "the secret of part {i} is on the stack"
        );
    }
    assert!(after.depth_of(&wrap_secret).is_none_or(|depth| depth < 512));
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
