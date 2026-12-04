//! The switch's piece 11 in Vault: an act signed in the format its use's rule writes, and the verdict of its
//! signature against the signer's pinned keys.

use crate::*;
use core_secret::DualSuite;

fn body(ks: &Keystore, h: &KeyHandle) -> ActBody {
    ActBody { vault: None, kind: Name::new("vault.test_kind"), payload: vec![1, 2, 3], signer: ks.public(h).unwrap(), seq: 1, parents: vec![], at: Moment(3), actor: None }
}

/// The promise: a root act is signed Ed25519 + SLH-DSA and its verdict says so; an act signed as before is a legacy,
/// classical-only mark, still verified, never reported alike. The door: a format-2 act is not counted by the
/// classical verifier, so the frame hands it to no fold; and pins of another signer refuse every act.
#[test]
fn a_root_act_is_signed_in_format_2_and_an_old_act_verifies_as_a_legacy_mark() {
    let mut ks = Keystore::in_memory();
    let (h, other) = (ks.generate(), ks.generate());
    let pinned = ks.signer_keys(&h).unwrap();
    let root = SignedAct::sign_for_use(body(&ks, &h), &ks, &h, SignatureUse::Root).unwrap();
    let old = SignedAct::sign(body(&ks, &h), &ks, &h).unwrap();
    assert_eq!(root.verify_verdict(&pinned), SignatureVerdict::Dual(DualSuite::Ed25519SlhDsa));
    assert_eq!(old.verify_verdict(&pinned), SignatureVerdict::LegacyClassicalOnly);
    assert!(old.verify() && old.parts().is_some(), "an old act still counts");
    assert!(!root.verify() && root.parts().is_none(), "a format-2 act waits for its signer's pins");
    assert_ne!(root.id(), old.id());
    let elsewhere = ks.signer_keys(&other).unwrap();
    assert_eq!((root.verify_verdict(&elsewhere), old.verify_verdict(&elsewhere)), (SignatureVerdict::Refused, SignatureVerdict::Refused));
    assert!(SignedAct::sign_for_use(body(&ks, &h), &ks, &other, SignatureUse::Root).is_none(), "the key is the body's signer");
}
