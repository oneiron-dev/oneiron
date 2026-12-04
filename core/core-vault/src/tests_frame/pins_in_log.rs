//! The switch's piece 11 in the log itself (live append, receive, an archive's order): the pins of a vault rooted now,
//! of a vault rooted before and pinned since, and of an incoming root count every format-2 act of their key, and a
//! format-2 act that arrives before the first act on a paired machine waits for it.

use super::*;
use crate::part::KIND_SIGNER_PINNED;
use core_secret::SignatureUse;

/// The promise: on a machine paired with the vault and holding no first act yet, a format-2 act of the root that
/// arrives first is held aside, and counts once the first act that pins its keys arrives. The door: a format-2 act
/// whose signer's pins the first act does not hold is then refused, not framed.
#[test]
fn a_format_2_act_that_arrives_before_the_first_act_waits_for_it() {
    let (ks, k, chain, _) = rooted();
    let act = SignedAct::sign_for_use(chain.next_body(OTHER_KIND, &"an act on the policy", Moment(2)), &ks, &k, SignatureUse::PolicyAct).unwrap();
    let mut paired = Machine::new();
    paired.apply(log::pin(&paired.view(), chain.vault()).unwrap());
    assert!(matches!(paired.receive(&act).unwrap(), Arrival::HeldAside(reasons) if reasons.contains(&HeldReason::FirstActMissing)));
    assert_eq!(paired.receive(chain.first()).unwrap(), Arrival::Framed);
    assert!(log::in_log(&paired.view(), &act.id()), "retried and framed once its pins arrived");

    let mut ks = ks;
    let (stranger, stranger_public) = key(&mut ks);
    let mut body = chain.next_body(OTHER_KIND, &"a stranger's act", Moment(2));
    (body.signer, body.seq) = (stranger_public, 1);
    let strangers = SignedAct::sign_for_use(body, &ks, &stranger, SignatureUse::PolicyAct).unwrap();
    let mut paired = Machine::new();
    paired.apply(log::pin(&paired.view(), chain.vault()).unwrap());
    assert!(matches!(paired.receive(&strangers).unwrap(), Arrival::HeldAside(_)));
    paired.receive(chain.first()).unwrap();
    assert!(!log::in_log(&paired.view(), &strangers.id()) && log::held(&paired.view(), &strangers.id()).is_none(), "set aside: no pins of its signer");
}

/// The door (the second readings of the switch's join 2, MED log.rs:520): a format-2 act forged in the root's name, whose
/// dual record another key signed, is refused when it arrives before the first act: its classical part is verified
/// before anything is held, so no peer fills the held table with acts in another signer's name. The root's own act is
/// still held and counts once the first act arrives.
#[test]
fn a_format_2_act_forged_in_a_signers_name_is_refused_not_held_before_the_first_act() {
    let (ks, k, chain, _) = rooted();
    let mut ks = ks;
    let (forger, _) = key(&mut ks);
    let body = chain.next_body(OTHER_KIND, &"a forged act on the policy", Moment(2));
    let signature = ks.sign_for_use(&forger, SignatureUse::PolicyAct, crate::PURPOSE_ACT_SIGNATURE, &body.canonical()).unwrap();
    let forged = SignedAct { body, signature };
    let own = SignedAct::sign_for_use(chain.next_body(OTHER_KIND, &"the root's act on the policy", Moment(2)), &ks, &k, SignatureUse::PolicyAct).unwrap();
    assert_eq!(forged.body.signer, own.body.signer, "the forged act names the root as its signer");
    let mut paired = Machine::new();
    paired.apply(log::pin(&paired.view(), chain.vault()).unwrap());
    assert_eq!(paired.receive(&forged).map(|_| ()).map_err(|r| r.word), Err(words::BAD_SIGNATURE));
    assert!(log::held(&paired.view(), &forged.id()).is_none(), "nothing of the forged act is held");
    assert!(matches!(paired.receive(&own).unwrap(), Arrival::HeldAside(reasons) if reasons.contains(&HeldReason::FirstActMissing)));
    paired.receive(chain.first()).unwrap();
    assert!(log::in_log(&paired.view(), &own.id()));
}

/// The promise: in a vault rooted before format 2, the root's act that pins its keys makes its next format-2 act count
/// in live append and in an archive's order ([`count_in_order`]), as the fold counts it. The door: a pin act whose
/// proof is of another vault pins nothing, and the format-2 act after it is refused by both.
#[test]
fn a_legacy_vaults_pins_count_in_live_append_and_in_an_archives_order() {
    let mut ks = Keystore::in_memory();
    let (k, kp) = key(&mut ks);
    let before = SignedAct::sign(start::first_act_body(kp, [4; 32], RootedBy::OwnerKey, Moment(1)), &ks, &k).unwrap();
    let mut chain = Chain::after(before.clone());
    let elsewhere = signer_pinned(&ks, &k, VaultId::of(&[b"another vault"])).unwrap();
    let mut refused_chain = chain.clone();
    chain.sign_next(&ks, &k, KIND_SIGNER_PINNED, &signer_pinned(&ks, &k, chain.vault()).unwrap(), Moment(2)).unwrap();
    refused_chain.sign_next(&ks, &k, KIND_SIGNER_PINNED, &elsewhere, Moment(2)).unwrap();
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

/// The door (outside reading of run 2, MED lib.rs:241): a first act whose dual signature its hash-based pin proves, but
/// whose lattice pin is no ML-DSA-87 key, is refused by every frame and by an archive's count: a rule cannot repair a
/// pin, so none stands that this build cannot read.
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
    assert_eq!(log::append(&Machine::new().view(), &act).unwrap_err().word, words::BAD_SIGNATURE);
    assert_eq!(fold_frame(&mut VaultPart::made(), &act).unwrap_err().word, words::BAD_SIGNATURE);
    assert!(!count_in_order(&[act]));
}
