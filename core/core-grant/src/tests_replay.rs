//! GR11 and GR28: the nonce of a presented proof is spent once, bound to the proof, in one batch
//! expected absent; of two spends of one nonce at most one lands, after a restart too.

use super::*;
use crate::replay::{SpentNonce, spend_nonce};

#[test]
fn gr11_a_nonce_of_a_proof_is_spent_once_and_two_spends_of_it_cannot_both_land() {
    let (store, mut write) = Store::open_in_memory();
    let spent = SpentNonce { proof: id("a pass"), nonce: id("nonce 1"), request: id("request a"), machine: id("machine a") };
    let before = store.snapshot();
    // Two requests carry the same nonce at once: both batches are made from one view.
    let first = spend_nonce(&before, &spent, vault_place()).expect("not spent yet");
    let second = spend_nonce(&before, &SpentNonce { request: id("request b"), ..spent.clone() }, vault_place()).expect("not spent in this view");
    apply(&mut write, first);
    assert!(write.apply(Change::from_batch(second, &stamp())).is_err(), "the second spend expects the row absent and does not land");
    // Once landed, the spend is in the Store: any later view refuses the replay.
    let after = store.snapshot();
    assert_eq!(spend_nonce(&after, &spent, vault_place()).unwrap_err().word, words::NONCE_SPENT);
    // The same nonce under another proof is another window.
    let other = SpentNonce { proof: id("another pass"), ..spent };
    assert!(spend_nonce(&after, &other, vault_place()).is_ok(), "a nonce is bound to the proof it was presented with");
}
