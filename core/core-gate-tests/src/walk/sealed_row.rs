//! The core's seal and open of a row (row seal-core; MILESTONES.md piece 13, the core half): the Owner states the
//! encryption policy with `setting.set` of `vault.crypto_policy` and reads it back, and under it one row of A is
//! sealed to another machine's receiving key and opened with that machine's key. Two key pairs in one process stand
//! for A and B: A is the Gate of a vault born now, B a keystore of its own. No pairing, no door, no second Gate.

use super::bench::*;
use super::crypto_policy::{in_force, next_revision, state};
use super::item_05_memory::{put, record};
use crate::open::Start;
use core_rows::store::View;
use core_secret::policy::Policy;
use core_secret::{AlgorithmId, Keystore, PolicyStanding, Sealing, words};

/// The policy the Owner states: revision 2, which withdraws an algorithm no list names.
fn stated() -> Policy {
    Policy { withdrawn: vec![AlgorithmId::HQC_5], ..next_revision(&Policy::default_of_the_build()) }
}

fn holds(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|window| window == needle)
}

/// `setting.set` of `vault.crypto_policy` states the policy; `setting.read` gives it back, the read every seal is
/// handed stands settled at it, and after a close and an open the vault reads it still.
#[test]
fn the_crypto_policy_is_stated_and_read_back() {
    let f = Folders::new();
    let mut a = start_a(&f);
    let policy = stated();
    done(state(&mut a, Caller::Owner, "the Owner states the policy", &policy, 7_000));
    assert_eq!(in_force(&mut a, Caller::Owner, "the policy read back", 7_010), policy.to_value());
    let read = a.read_state(at(7_020)).crypto_policy();
    assert_eq!((read.value, read.standing), (policy.to_value(), PolicyStanding::Settled), "the read a seal is handed");

    drop(a);
    let mut a = opened(open_in(&f, Start::OwnersKey, at(8_000)));
    assert_eq!(in_force(&mut a, Caller::Owner, "the policy after a close and an open", 8_010), policy.to_value());
}

/// Under the stated policy, a row A wrote is sealed to B's receiving key: B's key opens it to the row as it was
/// written; A's own keys, a third machine's and a capsule named as another row do not; and the capsule's bytes hold
/// nothing of the row's body.
#[test]
fn a_row_sealed_to_a_machines_key_is_opened_with_that_key_and_not_without_it() {
    let f = Folders::new();
    let mut a = start_a(&f);
    let policy = stated();
    done(state(&mut a, Caller::Owner, "the Owner states the policy", &policy, 7_000));
    let mut b = Keystore::in_memory();
    let to_b = b.receiving_key().expect("B's receiving key");

    const WORDS: &str = "the pear tree was pruned in february and set fruit in may";
    let key = put(&mut a, "a row to seal", &record(WORDS, "seal-core"), home(), at(7_100));
    let row = a.store.snapshot().get(&key).expect("the row is stored");
    assert!(holds(&row.body, WORDS.as_bytes()), "the stored body holds the words in the clear");

    let read = a.read_state(at(7_200)).crypto_policy();
    assert_eq!(read.value, policy.to_value(), "sealed under the stated policy");
    let (sealed, registration) = core_secret::seal_row_for_machine(&read, &to_b, &key, &row).and_then(Sealing::sealed).expect("sealed").into_parts();
    assert_eq!(registration.epoch, policy.revision, "at the stated revision");

    // With B's key: the row, whole.
    assert_eq!(b.open_sealed_row(&read, &key, &sealed).map_err(|refusal| refusal.word), Ok(row.clone()));
    // Without it: A's own keys, and a third machine's.
    assert_eq!(a.keystore.open_sealed_row(&read, &key, &sealed).map_err(|refusal| refusal.word), Err(words::NOT_SEALED_FOR_THIS_MACHINE));
    let mut c = Keystore::in_memory();
    c.receiving_key().expect("C's receiving key");
    assert_eq!(c.open_sealed_row(&read, &key, &sealed).map_err(|refusal| refusal.word), Err(words::NOT_SEALED_FOR_THIS_MACHINE));
    // B's key, the capsule named as another row: no.
    let other = put(&mut a, "another row", &record("another row", "seal-core, another"), home(), at(7_300));
    assert_eq!(b.open_sealed_row(&read, &other, &sealed).map_err(|refusal| refusal.word), Err(words::NOT_SEALED_FOR_THIS_MACHINE));
    // The sealed bytes alone: no run of the body's words, nor the body.
    assert!(!holds(sealed.as_bytes(), WORDS.as_bytes()) && !holds(sealed.as_bytes(), b"pear tree") && !holds(sealed.as_bytes(), &row.body));
}
