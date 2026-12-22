//! The core's seal and open of a row (row seal-core; MILESTONES.md piece 13, the core half): the Owner states the
//! encryption policy with `setting.set` of `vault.crypto_policy` and reads it back, and under it one row of A is
//! sealed to another machine's receiving key and opened with that machine's key. Two key pairs in one process stand
//! for A and B: A is the Gate of a vault born now, B a keystore of its own. No pairing, no door, no second Gate.

use super::crypto_policy::{next_revision};
use core_secret::policy::Policy;
use core_secret::{AlgorithmId};

/// The policy the Owner states: revision 2, which withdraws an algorithm no list names.
fn stated() -> Policy {
    Policy { withdrawn: vec![AlgorithmId::HQC_5], ..next_revision(&Policy::default_of_the_build()) }
}

fn holds(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|window| window == needle)
}
