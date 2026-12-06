//! The switch's piece 11 at the root: the first act pins the root's keys of every part and is signed in format 2; a
//! vault rooted before reads legacy until the root's one act signed both ways pins them.

use super::*;
use crate::part::{KIND_SIGNER_PINNED, PinnedFirstAct, PostQuantumPins};
use core_secret::{DualSuite, SignatureUse, SignatureVerdict};

/// An act of the chain's signer signed in `use_of`'s format, after the chain's last act.
fn next_for_use(ks: &Keystore, key: &KeyHandle, chain: &Chain, use_of: SignatureUse) -> SignedAct {
    SignedAct::sign_for_use(chain.next_body(Name::new("setting.value_set"), &"a value", Moment(2)), ks, key, use_of).unwrap()
}

/// The promise: a vault rooted now has its root's keys pinned from its first act, which is a dual signature meeting
/// the root's rule, so a format-2 act of the root counts in the log and in the fold. The doors: a first act that
/// carries pins but is signed in format 1 alone, or pins another key's, is refused by every frame.
#[test]
fn a_vault_rooted_now_pins_its_root_in_a_first_act_signed_format_2() {
    let (ks, k, chain, mut m) = rooted();
    let first = chain.first();
    assert_eq!(first.own_pins(), ks.signer_keys(&k));
    assert_eq!(first.verify_verdict(&first.own_pins().unwrap()), SignatureVerdict::Dual(DualSuite::Ed25519SlhDsa));
    assert!(first.read::<part::FirstAct>().is_some(), "a reader of the first act before the pins still reads it");
    assert!(first.parts().is_some() && checkpoint::check_first_act(first, &PairingPin { vault: chain.vault(), checkpoint: None, quorum: QuorumPolicy::owner_roots([first.body.signer]) }).is_ok());
    let policy_act = next_for_use(&ks, &k, &chain, SignatureUse::PolicyAct);
    assert!(matches!(m.receive(&policy_act).unwrap(), Arrival::Framed), "the log counts it by the first act's pins");
    assert!(policy_act.counts_after(Some(first)) && !policy_act.counts_after(None) && !policy_act.verify(), "a reader of an archive counts it by the same pins, and no reader without them");
    let (part, verdicts) = fold(&[first.clone(), policy_act.clone()], None);
    assert!(verdicts.iter().all(|(_, r)| r.is_ok()));
    assert_eq!(part.pins_of(&first.body.signer), ks.signer_keys(&k));
    assert_eq!(part.verdict_of(&policy_act), SignatureVerdict::Dual(DualSuite::Ed25519SlhDsa));

    let mut ks = ks;
    let other = ks.generate();
    let body = |pins: PostQuantumPins| {
        let mut body = start::first_act_body(first.body.signer, [9; 32], RootedBy::OwnerKey, Moment(1));
        body.payload = postcard::to_allocvec(&PinnedFirstAct { first: part::FirstAct { nonce: [9; 32], rooted_by: RootedBy::OwnerKey }, pins }).unwrap();
        body
    };
    let own = PostQuantumPins::of(&ks.signer_keys(&k).unwrap()).unwrap();
    let unproven = SignedAct::sign(body(own), &ks, &k).unwrap();
    let anothers = SignedAct::sign_for_use(body(PostQuantumPins::of(&ks.signer_keys(&other).unwrap()).unwrap()), &ks, &k, SignatureUse::Root).unwrap();
    for forged in [unproven, anothers] {
        assert_eq!(log::append(&Machine::new().view(), &forged).unwrap_err().word, words::BAD_SIGNATURE);
        assert_eq!(fold_frame(&mut VaultPart::made(), &forged).unwrap_err().word, words::BAD_SIGNATURE);
        assert!(forged.parts().is_none());
    }
}

/// The promise: a vault rooted before format 2 judges its root by the classical key alone (a format-1 act is a legacy
/// mark, a format-2 act is refused) until the root's one act, signed in format 1 and carrying its dual proof, pins
/// the keys; from then on a format-2 act of the root is a dual verdict. The doors: no one but the root pins, a pin is
/// never replaced, and a proof made for another vault pins nothing.
#[test]
fn a_vault_rooted_before_reads_legacy_until_the_roots_act_signed_both_ways_pins_it() {
    let mut ks = Keystore::in_memory();
    let (k, kp) = key(&mut ks);
    let (stranger, _) = key(&mut ks);
    let before = SignedAct::sign(start::first_act_body(kp, [3; 32], RootedBy::OwnerKey, Moment(1)), &ks, &k).unwrap();
    let mut chain = Chain::after(before.clone());
    let legacy = signed(&ks, &k, chain.vault(), OTHER_KIND, &"a frequent act", 2, vec![before.id()]);
    let (part, _) = fold(&[before.clone(), legacy.clone()], None);
    assert_eq!(part.pins_of(&kp), None);
    assert_eq!(part.verdict_of(&legacy), SignatureVerdict::LegacyClassicalOnly);
    assert_eq!(part.verdict_of(&next_for_use(&ks, &k, &chain, SignatureUse::PolicyAct)), SignatureVerdict::Refused);

    let payload = signer_pinned(&ks, &k, chain.vault()).unwrap();
    chain.sign_next(&ks, &k, KIND_SIGNER_PINNED, &payload, Moment(2)).unwrap();
    assert!(chain.acts()[1].verify(), "signed in format 1: every machine counts it");
    let after = next_for_use(&ks, &k, &chain, SignatureUse::PolicyAct);
    let (part, verdicts) = fold(&[before.clone(), chain.acts()[1].clone(), after.clone()], None);
    assert!(verdicts.iter().all(|(_, r)| r.is_ok()), "{verdicts:?}");
    assert_eq!(part.pins_of(&kp), ks.signer_keys(&k));
    assert_eq!(part.verdict_of(&after), SignatureVerdict::Dual(DualSuite::Ed25519SlhDsa));

    let refused = |acts: &[SignedAct]| fold(acts, None).1.last().unwrap().1.clone().unwrap_err().word;
    let pin_again = signed(&ks, &k, chain.vault(), KIND_SIGNER_PINNED, &payload, 3, vec![chain.acts()[1].id()]);
    assert_eq!(refused(&[before.clone(), chain.acts()[1].clone(), pin_again]), words::SIGNER_ALREADY_PINNED);
    let by_stranger = signed(&ks, &stranger, chain.vault(), KIND_SIGNER_PINNED, &signer_pinned(&ks, &stranger, chain.vault()).unwrap(), 1, vec![before.id()]);
    assert_eq!(refused(&[before.clone(), by_stranger]), words::NOT_THE_ROOT);
    let elsewhere = signer_pinned(&ks, &k, VaultId::of(&[b"another vault"])).unwrap();
    let of_another_vault = signed(&ks, &k, chain.vault(), KIND_SIGNER_PINNED, &elsewhere, 2, vec![before.id()]);
    assert_eq!(refused(&[before, of_another_vault]), words::BAD_SIGNATURE);
}
