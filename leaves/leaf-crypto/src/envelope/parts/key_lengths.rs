use std::sync::atomic::{AtomicUsize, Ordering};

use super::tests::{BOUND, Step, endpoints, fixture};
use super::{open, seal};
use crate::{CapsuleList, CapsulePart, Error, PartSecret};

#[test]
fn a_key_of_a_wrong_length_is_refused_before_any_step_runs() {
    let calls = [const { AtomicUsize::new(0) }; 2];
    let counted = calls.each_ref().map(|count| {
        Step(move |_: &[u8], _| {
            count.fetch_add(1, Ordering::Relaxed);
            Ok(PartSecret::from_slice(&[7; 32]))
        })
    });
    let steps = || calls.each_ref().map(|count| count.load(Ordering::Relaxed));
    let parts = [fixture(0x7f01, &counted[0]), fixture(0x7f02, &counted[1])];
    let private = PartSecret::from_slice(&[6; 32]);
    let (to, with) = endpoints(parts.each_ref(), &[5; 32], &private);
    let list = CapsuleList {
        class: BOUND.class,
        parts: parts
            .iter()
            .map(|part| CapsulePart {
                algorithm: part.facts.id,
                key_record: [9; 16],
                encapsulation: vec![0x45; 32],
            })
            .collect(),
    };
    let mut wrap_secret = [0; 32];
    let mut draw = |_: &mut [u8]| Ok(());
    for at in 0..2 {
        for len in [0, 31, 33] {
            let wrong = &[5u8; 33][..len];
            let mut recipients = to;
            recipients[at].public_key = wrong;
            let sealed = seal(&recipients, &BOUND, &mut draw, &mut wrap_secret);
            assert_eq!(sealed.err(), Some(Error::KemKeyRejected), "seal, part {at}");

            let mut keys = with;
            keys[at].public_key = wrong;
            assert_eq!(
                open(&list, &keys, &BOUND, &mut wrap_secret),
                Err(Error::OpenFailed)
            );
            let short = PartSecret::from_slice(&[6; 33][..len]);
            let mut keys = with;
            keys[at].secret_key = &short;
            assert_eq!(
                open(&list, &keys, &BOUND, &mut wrap_secret),
                Err(Error::OpenFailed)
            );
        }
    }
    assert_eq!(steps(), [0, 0], "all keys must pass before dispatch");
    assert_eq!(wrap_secret, [0; 32], "a refusal wrote a wrap secret");

    seal(&to, &BOUND, &mut draw, &mut wrap_secret).expect("seal");
    assert_eq!(steps(), [1, 1]);
    assert_eq!(open(&list, &with, &BOUND, &mut wrap_secret), Ok(false));
    assert_eq!(steps(), [2, 2]);
}
