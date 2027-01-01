//! The live log, archive and fold must agree on which legacy pins count.

use super::*;
use core_secret::SignatureUse;

#[test]
fn a_legacy_vaults_pins_count_in_live_append_and_in_an_archives_order() {
    let (ks, k, chain) = pinned_legacy();
    let elsewhere = signer_pinned(&ks, &k, VaultId::of(&[b"another vault"])).unwrap();
    let mut refused_chain = Chain::after(chain.first().clone());
    refused_chain.sign_next(&ks, &k, part::KIND_SIGNER_PINNED, &elsewhere, Moment(2)).unwrap();
    for (chain, counts) in [(chain, true), (refused_chain, false)] {
        let after = SignedAct::sign_for_use(chain.next_body(OTHER_KIND, &"an act on the policy", Moment(3)), &ks, &k, SignatureUse::PolicyAct).unwrap();
        let mut m = Machine::new();
        for act in chain.acts() {
            assert_eq!(m.receive(act).unwrap(), Arrival::Framed);
        }
        let all: Vec<SignedAct> = chain.acts().iter().cloned().chain([after.clone()]).collect();
        assert_eq!(m.receive(&after).map(|_| ()).map_err(|r| r.word), if counts { Ok(()) } else { Err(words::BAD_SIGNATURE) });
        assert_eq!(count_in_order(&all), counts, "an archive counts as the log does");
        assert_eq!(fold(&all, None).1.iter().all(|(_, r)| r.is_ok()), counts, "and as the fold does");
    }
}

// A truncated lattice pin at the first act must not stand, or that key can never verify.
#[test]
fn a_first_act_that_pins_a_malformed_lattice_key_is_refused() {
    use crate::part::{FirstAct, PinnedFirstAct, PostQuantumPins};
    let mut ks = Keystore::in_memory();
    let (k, kp) = key(&mut ks);
    let mut pins = PostQuantumPins::of(&ks.signer_keys(&k).unwrap()).unwrap();
    pins.lattice.truncate(100);
    let mut body = start::first_act_body(kp, [9; 32], RootedBy::OwnerKey, Moment(1));
    body.payload = postcard::to_allocvec(&PinnedFirstAct { first: FirstAct { nonce: [9; 32], rooted_by: RootedBy::OwnerKey }, pins }).unwrap();
    let act = SignedAct::sign_for_use(body, &ks, &k, SignatureUse::Root).unwrap();
    assert_eq!(log::append(&Machine::new().view(), &act).unwrap_err().word, words::BAD_SIGNATURE, "the log refuses a first act pinning a key it cannot read");
    assert!(!count_in_order(&[act]), "and an archive counts it no more than the log does");
}
